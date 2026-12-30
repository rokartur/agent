//! The middle-click paste switch, after T3 Code's `apps/desktop/src/app/DesktopPrimaryPaste.ts` at 3f4e5a2.

use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;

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

    /// The setting, waiting for the read that `detect` started: the window never sees a provisional value.
    pub fn enabled(&self) -> bool {
        *self.enabled.get_or_init(|| self.reading.lock().unwrap().take().and_then(|reading| reading.join().ok()).unwrap_or(true))
    }
}

/// GNOME applies the key's schema default (false since gsettings-desktop-schemas 50); elsewhere only a value the
/// user set is a choice. `dconf read` prints nothing for an unset key, but it is an optional package, so without it
/// the effective value decides. Anything that fails leaves the paste on, as Chromium has it.
#[cfg(target_os = "linux")]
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
