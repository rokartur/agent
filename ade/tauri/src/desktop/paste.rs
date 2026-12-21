//! Editing commands for whatever has the keyboard ("Paste as Text" among them) and the middle-click paste switch,
//! after T3 Code's `DesktopApplicationMenu.ts` and `apps/desktop/src/app/DesktopPrimaryPaste.ts` at 3f4e5a2.

use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;

use tauri::Webview;
use tauri_runtime_cef::cef::{Browser, ImplBrowser, ImplFrame};

/// One of Chromium's editing commands. `PasteAndMatchStyle` is the paste behind "Paste as Text", which Electron calls
/// `webContents.pasteAndMatchStyle()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteAndMatchStyle,
    Delete,
    SelectAll,
}

/// Runs `command` in whatever has the keyboard in `page`: its focused frame, the custom frontend's included.
pub fn edit(page: &Webview, command: Edit) -> Result<(), String> {
    let sent = page.with_webview(move |webview| {
        if let Some(view) = webview.downcast_ref::<tauri_runtime_cef::Webview>() {
            in_browser(&view.browser(), command);
        }
    });
    sent.map_err(|error| format!("The window did not take the editing command: {error}. Nothing was changed; use the keyboard shortcut instead."))
}

/// Runs `command` in `browser`'s focused frame. For the main thread, where a web view's callback runs.
pub fn in_browser(browser: &Browser, command: Edit) {
    let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame()) else { return };
    match command {
        Edit::Undo => frame.undo(),
        Edit::Redo => frame.redo(),
        Edit::Cut => frame.cut(),
        Edit::Copy => frame.copy(),
        Edit::Paste => frame.paste(),
        Edit::PasteAndMatchStyle => frame.paste_and_match_style(),
        Edit::Delete => frame.del(),
        Edit::SelectAll => frame.select_all(),
    }
}

/// Whether a middle click pastes the PRIMARY selection. Blink does it on every platform that has one; the desktop's
/// own setting decides, and only Linux has such a setting.
pub struct PrimaryPaste {
    reading: Mutex<Option<JoinHandle<bool>>>,
    enabled: OnceLock<bool>,
}

impl PrimaryPaste {
    /// Starts reading the setting, off the thread that starts the app. `forced` is the test harness's answer.
    pub fn detect(forced: Option<bool>) -> PrimaryPaste {
        let enabled = OnceLock::new();
        if let Some(forced) = forced {
            let _ = enabled.set(forced);
        }
        #[cfg(target_os = "linux")]
        let reading = match forced {
            None => std::thread::Builder::new().name("ade-primary-paste".into()).spawn(|| gtk_primary_paste(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(), run)).ok(),
            Some(_) => None,
        };
        #[cfg(not(target_os = "linux"))]
        let reading = None;
        PrimaryPaste { reading: Mutex::new(reading), enabled }
    }

    /// The setting, waiting for the read that `detect` started: the page never sees a provisional value.
    pub fn enabled(&self) -> bool {
        *self.enabled.get_or_init(|| self.reading.lock().unwrap().take().and_then(|reading| reading.join().ok()).unwrap_or(true))
    }
}

/// GNOME applies the key's schema default (false since gsettings-desktop-schemas 50); elsewhere only a value the
/// user set is a choice. `dconf read` prints nothing for an unset key, but it is an optional package, so without it
/// the effective value decides. Anything that fails leaves the paste on, as Chromium has it.
#[cfg(any(target_os = "linux", test))]
fn gtk_primary_paste(desktop: Option<&str>, run: impl Fn(&str, &[&str]) -> Option<String>) -> bool {
    let gsettings = || run("gsettings", &["get", "org.gnome.desktop.interface", "gtk-enable-primary-paste"]);
    let gnome = desktop.is_some_and(|desktop| desktop.to_uppercase().split(':').any(|name| name == "GNOME"));
    let output = if gnome { gsettings() } else { run("dconf", &["read", "/org/gnome/desktop/interface/gtk-enable-primary-paste"]).or_else(gsettings) };
    output.is_none_or(|output| output.trim() != "false")
}

/// What `program` prints, if it ends well within a second.
#[cfg(target_os = "linux")]
fn run(program: &str, arguments: &[&str]) -> Option<String> {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let mut child = Command::new(program).args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut output = String::new();
    child.stdout.take()?.read_to_string(&mut output).ok()?;
    status.success().then_some(output)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Runs the read against canned tools and reports which ones it asked, in order.
    fn read(desktop: Option<&str>, gsettings: Option<&str>, dconf: Option<&str>) -> (bool, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let enabled = gtk_primary_paste(desktop, |program, arguments| {
            asked.borrow_mut().push(format!("{program} {}", arguments.join(" ")));
            let output = if program == "gsettings" { gsettings } else { dconf };
            output.map(String::from)
        });
        (enabled, asked.into_inner())
    }

    const GSETTINGS: &str = "gsettings get org.gnome.desktop.interface gtk-enable-primary-paste";
    const DCONF: &str = "dconf read /org/gnome/desktop/interface/gtk-enable-primary-paste";

    #[test]
    fn gnome_decides_by_the_effective_value() {
        assert_eq!(read(Some("GNOME"), Some("false\n"), Some("true\n")), (false, vec![GSETTINGS.to_string()]));
        assert_eq!(read(Some("ubuntu:gnome"), Some("true\n"), None), (true, vec![GSETTINGS.to_string()]));
        assert_eq!(read(Some("GNOME-Classic:GNOME"), None, Some("false\n")), (true, vec![GSETTINGS.to_string()]), "a failed read leaves the paste on");
        // A desktop that only mentions GNOME in a longer name is not GNOME.
        assert_eq!(read(Some("GNOME-Flashback"), Some("false\n"), None).1, [DCONF, GSETTINGS]);
    }

    #[test]
    fn elsewhere_only_a_value_the_user_set_turns_it_off() {
        assert_eq!(read(Some("KDE"), Some("false\n"), Some("false\n")), (false, vec![DCONF.to_string()]));
        // An unset key prints nothing: the schema default is not the user's choice.
        assert_eq!(read(Some("KDE"), Some("false\n"), Some("")), (true, vec![DCONF.to_string()]));
        assert_eq!(read(None, Some("true\n"), Some("true\n")), (true, vec![DCONF.to_string()]));
        // Without dconf the effective value decides.
        assert_eq!(read(Some("sway"), Some("false\n"), None), (false, vec![DCONF.to_string(), GSETTINGS.to_string()]));
        assert_eq!(read(Some("sway"), None, None), (true, vec![DCONF.to_string(), GSETTINGS.to_string()]));
    }

    #[test]
    fn the_harness_answer_wins_and_other_systems_have_no_such_setting() {
        assert!(!PrimaryPaste::detect(Some(false)).enabled());
        assert!(PrimaryPaste::detect(Some(true)).enabled());
        if !cfg!(target_os = "linux") {
            let primary = PrimaryPaste::detect(None);
            assert!(primary.enabled() && primary.enabled());
        }
    }
}
